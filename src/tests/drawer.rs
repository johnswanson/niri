use client::ClientId;
use insta::assert_snapshot;
use niri_config::{Action, MruDirection, MruFilter, MruScope};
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

// Sets up a fixture with a 1920×1080 output, a rule that opens windows titled "drawer" in the
// Drawer, and one focused workspace window titled "first".
fn set_up_with_drawer_rule(extra_rule_lines: &str) -> (Fixture, ClientId, WlSurface) {
    let config = format!(
        r#"
        window-rule {{
            match title="drawer"
            open-in-drawer true
            {extra_rule_lines}
        }}
        "#
    );
    let config = niri_config::Config::parse_mem(&config).unwrap();

    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let first = open_window(&mut f, id, "first", |_| ());
    let _ = f.client(id).window(&first).recent_configures();

    (f, id, first)
}

// Opens a window with this title. `before_initial_commit` can send more requests before the
// initial commit.
fn open_window(
    f: &mut Fixture,
    id: ClientId,
    title: &str,
    before_initial_commit: impl FnOnce(&mut client::Window),
) -> WlSurface {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title(title);
    before_initial_commit(window);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    surface
}

fn drawer_titles(f: &mut Fixture) -> Vec<String> {
    titles(f.niri().layout.drawer().windows())
}

fn workspace_titles(f: &mut Fixture) -> Vec<String> {
    let ws = f.niri().layout.active_workspace().unwrap();
    titles(ws.windows())
}

// Describes the fullscreen state of the only Drawer window: windowed fullscreen (wfs) and true
// fullscreen (fs), as committed and as pending.
fn drawer_fullscreen_state(f: &mut Fixture) -> String {
    use crate::layout::LayoutElement as _;

    let mapped = f.niri().layout.drawer().windows().next().unwrap();
    format!(
        "wfs {}, pending wfs {}, fs {}, pending fs {}",
        mapped.is_windowed_fullscreen(),
        mapped.is_pending_windowed_fullscreen(),
        mapped.sizing_mode().is_fullscreen(),
        mapped.pending_sizing_mode().is_fullscreen(),
    )
}

fn titles<'a>(windows: impl Iterator<Item = &'a crate::window::Mapped>) -> Vec<String> {
    windows
        .map(|mapped| {
            crate::utils::with_toplevel_role(mapped.toplevel(), |role| role.title.clone()).unwrap()
        })
        .collect()
}

#[test]
fn rule_matched_window_opens_in_the_closed_drawer_without_focus() {
    let (mut f, id, first) = set_up_with_drawer_rule("");

    let window = open_window(&mut f, id, "drawer", |_| ());

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_eq!(workspace_titles(&mut f), ["first"]);
    assert!(!f.niri().layout.drawer().is_open());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));

    // The initial configure already has the size of a Drawer column: the Drawer is 640 px wide,
    // less a 16 px gap on each side. The window is never activated.
    assert_snapshot!(
        f.client(id).window(&window).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: []"
    );
    // The focused workspace window got no configure: it keeps its size and its Activated state.
    assert_snapshot!(f.client(id).window(&first).format_recent_configures(), @"");
}

#[test]
fn rule_matched_window_opens_in_the_open_drawer_without_focus() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    do_action(&mut f, Action::ToggleDrawer);
    f.niri_complete_animations();

    let window = open_window(&mut f, id, "drawer", |_| ());

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_eq!(workspace_titles(&mut f), ["first"]);
    assert!(f.niri().layout.drawer().is_open());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    assert_snapshot!(
        f.client(id).window(&window).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: []"
    );
}

#[test]
fn rule_matched_windows_open_as_separate_drawer_columns() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");

    open_window(&mut f, id, "drawer", |_| ());
    open_window(&mut f, id, "drawer", |_| ());

    let drawer = f.niri().layout.drawer();
    assert_eq!(drawer.windows().count(), 2);
    let layouts: Vec<_> = drawer
        .tiles_with_ipc_layouts()
        .map(|(_, layout)| layout.pos_in_scrolling_layout)
        .collect();
    assert_eq!(layouts, [Some((1, 1)), Some((2, 1))]);
}

#[test]
fn rule_matched_window_can_be_moved_out_of_the_drawer() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    let window = open_window(&mut f, id, "drawer", |_| ());
    let _ = f.client(id).window(&window).recent_configures();

    do_action(&mut f, Action::MoveWindowOutOfDrawer);
    f.double_roundtrip(id);

    assert_eq!(drawer_titles(&mut f), [] as [&str; 0]);
    assert_eq!(workspace_titles(&mut f), ["first", "drawer"]);
    assert_eq!(focused_title(&mut f).as_deref(), Some("drawer"));
    assert_snapshot!(
        f.client(id).window(&window).format_recent_configures(),
        @"size: 936 × 1048, bounds: 1888 × 1048, states: [Activated]"
    );
}

#[test]
fn unmatched_window_opens_on_the_workspace_while_the_drawer_is_open() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    open_window(&mut f, id, "drawer", |_| ());
    do_action(&mut f, Action::FocusDrawerToggle);
    f.niri_complete_animations();
    assert!(f.niri().layout.drawer_has_focus());

    let unmatched = open_window(&mut f, id, "second", |_| ());
    open_window(&mut f, id, "drawer", |_| ());

    assert_eq!(drawer_titles(&mut f), ["drawer", "drawer"]);
    assert_eq!(workspace_titles(&mut f), ["first", "second"]);
    assert!(f.niri().layout.drawer().is_open());
    // The Drawer keeps focus: a window that opens on the workspace does not take it.
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("drawer"));
    assert_snapshot!(
        f.client(id).window(&unmatched).format_recent_configures(),
        @"size: 936 × 1048, bounds: 1888 × 1048, states: []"
    );
}

#[test]
fn rule_matched_window_under_the_open_fullscreen_rule_opens_in_windowed_fullscreen() {
    let (mut f, id, _first) = set_up_with_drawer_rule("open-fullscreen true");

    let window = open_window(&mut f, id, "drawer", |_| ());

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    // The window is told that it is fullscreen, at the size of a Drawer tile.
    assert_snapshot!(
        f.client(id).window(&window).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Fullscreen]"
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs true, pending wfs true, fs false, pending fs false"
    );
}

#[test]
fn rule_matched_window_that_maps_fullscreen_opens_in_windowed_fullscreen() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");

    let window = open_window(&mut f, id, "drawer", |window| window.set_fullscreen(None));

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_snapshot!(
        f.client(id).window(&window).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Fullscreen]"
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs true, pending wfs true, fs false, pending fs false"
    );
}

#[test]
fn open_fullscreen_false_keeps_a_drawer_window_that_wants_fullscreen_an_ordinary_tile() {
    let (mut f, id, _first) = set_up_with_drawer_rule("open-fullscreen false");

    let window = open_window(&mut f, id, "drawer", |window| window.set_fullscreen(None));

    assert_snapshot!(
        f.client(id).window(&window).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: []"
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs false, fs false, pending fs false"
    );
}

#[test]
fn drawer_rule_wins_over_open_on_workspace_and_open_floating() {
    let (mut f, id, _first) = set_up_with_drawer_rule(
        r#"
        open-on-output "headless-1"
        open-floating true
        "#,
    );

    open_window(&mut f, id, "drawer", |_| ());

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_eq!(workspace_titles(&mut f), ["first"]);
    let drawer = f.niri().layout.drawer();
    assert!(drawer.windows().all(|mapped| !mapped.is_floating()));
}

#[test]
fn rule_matched_window_that_asks_for_fullscreen_before_mapping_opens_in_windowed_fullscreen() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title("drawer");
    window.commit();
    f.roundtrip(id);

    // The request arrives after the initial configure.
    let window = f.client(id).window(&surface);
    window.set_fullscreen(None);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    assert_snapshot!(
        f.client(id).window(&surface).format_recent_configures(),
        @"
    size: 608 × 1048, bounds: 608 × 1048, states: []
    size: 608 × 1048, bounds: 608 × 1048, states: [Fullscreen]
    "
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs true, pending wfs true, fs false, pending fs false"
    );
}

#[test]
fn rule_matched_window_that_takes_back_its_fullscreen_request_before_mapping_opens_as_a_tile() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title("drawer");
    window.set_fullscreen(None);
    window.commit();
    f.roundtrip(id);

    // The request arrives after the initial configure.
    let window = f.client(id).window(&surface);
    window.unset_fullscreen();
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    assert_snapshot!(
        f.client(id).window(&surface).format_recent_configures(),
        @"
    size: 608 × 1048, bounds: 608 × 1048, states: [Fullscreen]
    size: 608 × 1048, bounds: 608 × 1048, states: []
    "
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs false, fs false, pending fs false"
    );
}

#[test]
fn fullscreen_request_from_a_drawer_window_gives_windowed_fullscreen() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    let surface = open_window(&mut f, id, "drawer", |_| ());
    let _ = f.client(id).window(&surface).recent_configures();

    let window = f.client(id).window(&surface);
    window.set_fullscreen(None);
    window.commit();
    f.double_roundtrip(id);

    // The window is told that it is fullscreen, and keeps the size of its tile.
    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_snapshot!(
        f.client(id).window(&surface).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Fullscreen]"
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs true, fs false, pending fs false"
    );

    f.client(id).window(&surface).ack_last_and_commit();
    f.double_roundtrip(id);
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs true, pending wfs true, fs false, pending fs false"
    );

    // An unfullscreen request returns it to an ordinary tile.
    let window = f.client(id).window(&surface);
    window.unset_fullscreen();
    window.commit();
    f.double_roundtrip(id);

    assert_snapshot!(
        f.client(id).window(&surface).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: []"
    );

    f.client(id).window(&surface).ack_last_and_commit();
    f.double_roundtrip(id);
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs false, fs false, pending fs false"
    );
}

#[test]
fn fullscreen_actions_on_a_drawer_window_give_windowed_fullscreen() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    let surface = open_window(&mut f, id, "drawer", |_| ());
    let _ = f.client(id).window(&surface).recent_configures();
    let window_id = f
        .niri()
        .layout
        .drawer()
        .windows()
        .next()
        .unwrap()
        .id()
        .get();

    do_action(&mut f, Action::FullscreenWindowById(window_id));
    f.double_roundtrip(id);

    assert_snapshot!(
        f.client(id).window(&surface).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Fullscreen]"
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs true, fs false, pending fs false"
    );

    do_action(&mut f, Action::UnsetWindowFullscreenById(window_id));
    f.double_roundtrip(id);
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs false, fs false, pending fs false"
    );

    do_action(&mut f, Action::SetWindowFullscreenById(window_id));
    f.double_roundtrip(id);
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs true, fs false, pending fs false"
    );
}

#[test]
fn rule_matched_window_takes_its_default_width_from_the_drawer() {
    let (mut f, id, _first) = set_up_with_drawer_rule("default-column-width { proportion 0.5; }");

    let window = open_window(&mut f, id, "drawer", |_| ());

    // Half of the 640 px wide Drawer, less the gaps.
    assert_snapshot!(
        f.client(id).window(&window).format_recent_configures(),
        @"size: 296 × 1048, bounds: 608 × 1048, states: []"
    );
}

#[test]
fn open_focused_false_keeps_the_active_window_of_the_drawer() {
    let (mut f, id, _first) = set_up_with_drawer_rule(
        r#"
        }
        window-rule {
            match title="background"
            open-in-drawer true
            open-focused false
        "#,
    );

    open_window(&mut f, id, "drawer", |_| ());
    open_window(&mut f, id, "background", |_| ());
    assert_eq!(drawer_titles(&mut f), ["drawer", "background"]);

    // The action moves out the active window of the Drawer.
    do_action(&mut f, Action::MoveWindowOutOfDrawer);
    f.double_roundtrip(id);

    assert_eq!(drawer_titles(&mut f), ["background"]);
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

#[test]
fn rule_matched_window_opening_in_the_focused_drawer_gets_keyboard_focus() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    open_window(&mut f, id, "drawer", |_| ());
    do_action(&mut f, Action::FocusDrawerToggle);
    f.double_roundtrip(id);
    assert_eq!(focused_title(&mut f).as_deref(), Some("drawer"));

    // The rule matches by regex, so this title matches too.
    open_window(&mut f, id, "second drawer", |_| ());

    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("second drawer"));
}

// Sets up `first` with focus on the workspace and `second` in the closed Drawer.
fn set_up_second_in_closed_drawer() -> (Fixture, ClientId) {
    let (mut f, id, _first, _second) = set_up();
    do_action(&mut f, Action::MoveWindowToDrawer);
    f.double_roundtrip(id);
    assert!(!f.niri().layout.drawer().is_open());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    (f, id)
}

#[test]
fn focus_window_by_id_opens_the_closed_drawer_and_focuses_the_window() {
    let (mut f, id) = set_up_second_in_closed_drawer();
    let second_id = f.niri().layout.drawer().windows().next().unwrap().id();

    do_action(&mut f, Action::FocusWindow(second_id.get()));
    f.double_roundtrip(id);

    assert!(f.niri().layout.drawer().is_open());
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
}

#[test]
fn recent_windows_switcher_lists_a_drawer_window_in_every_scope_and_focuses_it() {
    for scope in [MruScope::All, MruScope::Output, MruScope::Workspace] {
        let (mut f, id) = set_up_second_in_closed_drawer();
        let second_id = f.niri().layout.drawer().windows().next().unwrap().id();

        // The switcher opens on the window after the focused one: the only other window.
        let advance = Action::MruAdvance {
            direction: MruDirection::Forward,
            scope: Some(scope),
            filter: None,
        };
        do_action(&mut f, advance);
        assert_eq!(
            f.niri().window_mru_ui.current_window_id(),
            Some(second_id),
            "{scope:?}"
        );

        do_action(&mut f, Action::MruConfirm);
        f.double_roundtrip(id);

        assert!(f.niri().layout.drawer().is_open(), "{scope:?}");
        assert!(f.niri().layout.drawer_has_focus(), "{scope:?}");
        assert_eq!(
            focused_title(&mut f).as_deref(),
            Some("second"),
            "{scope:?}"
        );
    }
}

#[test]
fn focus_window_previous_reaches_a_drawer_window_in_every_scope() {
    for scope in [MruScope::All, MruScope::Output, MruScope::Workspace] {
        let (mut f, id) = set_up_second_in_closed_drawer();

        do_action(&mut f, Action::FocusWindowPrevious(scope, MruFilter::All));
        f.double_roundtrip(id);

        assert!(f.niri().layout.drawer_has_focus(), "{scope:?}");
        assert_eq!(
            focused_title(&mut f).as_deref(),
            Some("second"),
            "{scope:?}"
        );
    }
}

#[test]
fn move_column_to_workspace_bind_takes_the_focused_drawer_window_out() {
    let (mut f, id) = set_up_second_in_closed_drawer();
    do_action(&mut f, Action::FocusDrawerToggle);
    f.double_roundtrip(id);
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));

    do_action(&mut f, Action::MoveColumnToWorkspaceDown(true));
    f.double_roundtrip(id);

    assert_eq!(drawer_titles(&mut f), [""; 0]);
    // The second workspace of the output is the active one now, and holds the window.
    let mon = f.niri().layout.active_monitor_ref().unwrap();
    assert_eq!(mon.active_workspace_idx(), 1);
    assert_eq!(workspace_titles(&mut f), ["second"]);
    assert!(!f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));
}

#[test]
fn fullscreen_window_with_the_drawer_in_focus_gives_its_window_windowed_fullscreen() {
    let (mut f, id, first, second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    do_action(&mut f, Action::FocusDrawerToggle);
    f.double_roundtrip(id);
    assert!(f.niri().layout.drawer_has_focus());
    let _ = f.client(id).window(&first).recent_configures();
    let _ = f.client(id).window(&second).recent_configures();

    do_action(&mut f, Action::FullscreenWindow);
    f.double_roundtrip(id);

    assert_snapshot!(
        f.client(id).window(&second).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Activated, Fullscreen]"
    );
    assert_snapshot!(
        drawer_fullscreen_state(&mut f),
        @"wfs false, pending wfs true, fs false, pending fs false"
    );
    // The workspace window got no new configure.
    assert_snapshot!(f.client(id).window(&first).format_recent_configures(), @"");
    assert_eq!(workspace_titles(&mut f), ["first"]);
}

fn pointer_window_title(f: &mut Fixture) -> Option<String> {
    let (window, _) = f.niri().pointer_contents.window.clone()?;
    let toplevel = window.toplevel().unwrap();
    crate::utils::with_toplevel_role(toplevel, |role| role.title.clone())
}

#[test]
fn click_on_a_drawer_window_in_the_overview_is_real_input() {
    let (mut f, id, _first, _second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    do_action(&mut f, Action::OpenDrawer);
    do_action(&mut f, Action::ToggleOverview);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    assert!(f.niri().layout.is_overview_open());
    assert_eq!(f.niri().keyboard_focus, KeyboardFocus::Overview);

    // The Drawer is not zoomed out: its window is where it is in the normal view.
    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, 1340, 60, 1920, 1080);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Pressed);
    pointer.frame();
    f.double_roundtrip(id);
    // The press went to the window: no grab took the pointer focus away from it.
    let seat_pointer = f.niri().seat.get_pointer().unwrap();
    assert!(seat_pointer.current_focus().is_some());
    assert!(f.niri().layout.drawer_has_focus());

    let pointer = f.client(id).state.virtual_pointer();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Released);
    pointer.frame();
    f.double_roundtrip(id);

    assert!(f.niri().layout.is_overview_open());
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(pointer_window_title(&mut f).as_deref(), Some("second"));
    let contents = &f.niri().pointer_contents;
    assert!(contents.surface.is_some());
    assert!(!contents.overview);
    // Keys go to the Drawer window too.
    assert_eq!(focused_title(&mut f).as_deref(), Some("second"));

    // At zoom 0.5 the miniature of the workspace starts at (480, 270), and `first` is 8 px
    // inside it. A click there only activates the window, which closes the overview.
    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, 500, 290, 1920, 1080);
    pointer.frame();
    f.double_roundtrip(id);
    assert_eq!(pointer_window_title(&mut f).as_deref(), Some("first"));
    let contents = &f.niri().pointer_contents;
    assert!(contents.surface.is_none());
    assert!(contents.overview);

    click(&mut f, id, 500, 290);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    assert!(!f.niri().layout.is_overview_open());
    assert!(!f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
}

#[test]
fn focused_fullscreen_window_takes_the_clicks_where_the_open_drawer_is_hidden() {
    let (mut f, id, first, _second) = set_up();

    do_action(&mut f, Action::MoveWindowToDrawer);
    do_action(&mut f, Action::FullscreenWindow);
    f.double_roundtrip(id);
    let window = f.client(id).window(&first);
    window.set_size(1920, 1080);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_complete_animations();

    do_action(&mut f, Action::OpenDrawer);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    assert!(f.niri().layout.drawer().is_open());

    click(&mut f, id, 1340, 60);
    assert_eq!(pointer_window_title(&mut f).as_deref(), Some("first"));
    assert!(!f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    assert!(f.niri().layout.drawer().is_open());

    // With focus the Drawer shows over the fullscreen window and takes the click.
    do_action(&mut f, Action::FocusDrawerToggle);
    f.double_roundtrip(id);
    click(&mut f, id, 1340, 60);
    assert_eq!(pointer_window_title(&mut f).as_deref(), Some("second"));
    assert!(f.niri().layout.drawer_has_focus());

    // A click on the fullscreen window beside the Drawer hides the Drawer again.
    click(&mut f, id, 60, 60);
    assert!(!f.niri().layout.drawer_has_focus());
    click(&mut f, id, 1340, 60);
    assert_eq!(pointer_window_title(&mut f).as_deref(), Some("first"));
    assert!(!f.niri().layout.drawer_has_focus());
}

// Opens a window with this title whose parent is `parent`.
fn open_child(f: &mut Fixture, id: ClientId, title: &str, parent: &WlSurface) -> WlSurface {
    let parent = f.client(id).window(parent).xdg_toplevel.clone();
    open_window(f, id, title, |window| window.set_parent(Some(&parent)))
}

fn floating_drawer_titles(f: &mut Fixture) -> Vec<String> {
    let drawer = f.niri().layout.drawer();
    titles(drawer.windows().filter(|mapped| mapped.is_floating()))
}

#[test]
fn dialog_of_a_focused_drawer_window_floats_in_the_drawer_and_takes_focus() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    let parent = open_window(&mut f, id, "drawer", |_| ());
    do_action(&mut f, Action::FocusDrawerToggle);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    assert_eq!(focused_title(&mut f).as_deref(), Some("drawer"));

    // The parent takes the size of its tile.
    let window = f.client(id).window(&parent);
    window.set_size(608, 1048);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    let _ = f.client(id).window(&parent).recent_configures();

    let dialog = open_child(&mut f, id, "dialog", &parent);

    assert_eq!(drawer_titles(&mut f), ["drawer", "dialog"]);
    assert_eq!(floating_drawer_titles(&mut f), ["dialog"]);
    assert_eq!(workspace_titles(&mut f), ["first"]);
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("dialog"));
    // The dialog picks its own size, within the bounds of the Drawer.
    assert_snapshot!(
        f.client(id).window(&dialog).format_recent_configures(),
        @"
    size: 0 × 0, bounds: 1920 × 1080, states: []
    size: 100 × 100, bounds: 1920 × 1080, states: [Activated]
    "
    );
    assert_snapshot!(
        f.client(id).window(&parent).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: []"
    );

    // The parent is 608 × 1048 at (16, 16) in the Drawer, and the dialog is 100 × 100.
    let drawer = f.niri().layout.drawer();
    let rect = drawer.active_window_visual_rectangle().unwrap();
    let area = drawer.area();
    assert_eq!(
        (rect.loc - area.loc, rect.size),
        ((270., 490.).into(), (100., 100.).into())
    );

    // Closing the dialog returns focus to its parent.
    let window = f.client(id).window(&dialog);
    window.attach_null();
    window.commit();
    f.double_roundtrip(id);

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(focused_title(&mut f).as_deref(), Some("drawer"));
    assert_snapshot!(
        f.client(id).window(&parent).format_recent_configures(),
        @"size: 608 × 1048, bounds: 608 × 1048, states: [Activated]"
    );
}

#[test]
fn dialog_of_a_drawer_window_is_on_the_output_only_while_the_drawer_is_open() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    let output = f.niri_output(1);
    let parent = open_window(&mut f, id, "drawer", |_| ());

    // The Drawer is closed, and the workspace has focus.
    open_child(&mut f, id, "dialog", &parent);

    assert_eq!(floating_drawer_titles(&mut f), ["dialog"]);
    assert!(!f.niri().layout.drawer().is_open());
    assert_eq!(focused_title(&mut f).as_deref(), Some("first"));
    assert_eq!(f.niri().layout.windows_for_output(&output).count(), 1);

    do_action(&mut f, Action::ToggleDrawer);
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.windows_for_output(&output).count(), 3);

    do_action(&mut f, Action::CloseDrawer);
    f.niri_complete_animations();
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.windows_for_output(&output).count(), 1);
}

#[test]
fn rule_matched_dialog_of_a_drawer_window_floats_in_the_drawer() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    let parent = open_window(&mut f, id, "drawer", |_| ());

    open_child(&mut f, id, "drawer", &parent);

    assert_eq!(drawer_titles(&mut f), ["drawer", "drawer"]);
    assert_eq!(floating_drawer_titles(&mut f), ["drawer"]);
}

#[test]
fn rule_matched_window_with_a_workspace_parent_is_tiled_in_the_drawer() {
    let (mut f, id, first) = set_up_with_drawer_rule("");

    open_child(&mut f, id, "drawer", &first);

    assert_eq!(drawer_titles(&mut f), ["drawer"]);
    assert_eq!(floating_drawer_titles(&mut f), [] as [&str; 0]);
    assert_eq!(workspace_titles(&mut f), ["first"]);
}

#[test]
fn dialog_of_a_drawer_window_that_wants_fullscreen_floats_in_windowed_fullscreen() {
    let (mut f, id, _first) = set_up_with_drawer_rule("");
    let parent = open_window(&mut f, id, "drawer", |_| ());

    let parent_toplevel = f.client(id).window(&parent).xdg_toplevel.clone();
    let dialog = open_window(&mut f, id, "dialog", |window| {
        window.set_parent(Some(&parent_toplevel));
        window.set_fullscreen(None);
    });

    assert_eq!(floating_drawer_titles(&mut f), ["dialog"]);
    assert_snapshot!(
        f.client(id).window(&dialog).format_recent_configures(),
        @"
    size: 0 × 0, bounds: 1920 × 1080, states: [Fullscreen]
    size: 100 × 100, bounds: 1920 × 1080, states: [Fullscreen]
    "
    );
    use crate::layout::LayoutElement as _;
    let drawer = f.niri().layout.drawer();
    let mapped = drawer
        .windows()
        .find(|mapped| mapped.is_floating())
        .unwrap();
    assert!(mapped.is_windowed_fullscreen());
    assert!(!mapped.pending_sizing_mode().is_fullscreen());
}
