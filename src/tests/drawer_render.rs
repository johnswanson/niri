use client::{ClientId, LayerConfigureProps};
use niri_config::{Action, Config};
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Anchor;
use wayland_client::protocol::wl_surface::WlSurface;

use super::screen::{render_output, Screen};
use super::*;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const YELLOW: [u8; 4] = [255, 255, 0, 255];
// The Drawer's panel in these tests.
const MAGENTA: [u8; 4] = [255, 0, 255, 255];

fn rgb([r, g, b, _]: [u8; 4]) -> [u8; 3] {
    [r, g, b]
}

fn do_action(f: &mut Fixture, id: ClientId, action: Action) {
    helpers::do_action(f, action);
    f.niri_complete_animations();
    f.double_roundtrip(id);
}

fn open_window(
    f: &mut Fixture,
    id: ClientId,
    title: &str,
    color: [u8; 4],
    (width, height): (u16, u16),
    parent: Option<&WlSurface>,
) -> WlSurface {
    let parent = parent.map(|parent| f.client(id).window(parent).xdg_toplevel.clone());

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title(title);
    window.set_parent(parent.as_ref());
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer_of_color(rgb(color));
    window.set_size(width, height);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_complete_animations();

    surface
}

fn render(f: &mut Fixture) -> Screen {
    render_output(f, 1)
}

struct Windows {
    tiled: WlSurface,
    in_drawer: WlSurface,
}

// Sets up a 1280×720 output. Each window is of one color, and no window has a border or a focus
// ring.
//
// - The Drawer is open, with a magenta panel. It covers the right third of the output, from x =
//   853.
// - The red window `tiled` is the one column of the workspace, 1200 × 600 from (16, 16): it passes
//   under the Drawer.
// - The blue window `in-drawer` is the one column of the Drawer, 300 × 600 from (869, 16).
// - The green window `floating` floats on the workspace, 100 × 100 from (1100, 50), over the
//   Drawer. It has focus.
fn set_up() -> (Fixture, ClientId, Windows) {
    set_up_with_drawer_config("")
}

// Like `set_up()`, with `drawer_config` added to the `drawer {}` section of the config.
fn set_up_with_drawer_config(drawer_config: &str) -> (Fixture, ClientId, Windows) {
    let config = r##"
        layout {
            focus-ring { off; }
            border { off; }
        }
        drawer {
            background-color "#ff00ff"
            DRAWER_CONFIG
        }
        hotkey-overlay {
            skip-at-startup
        }
        window-rule {
            match title="floating"
            open-floating true
            default-floating-position x=1100 y=50 relative-to="top-left"
        }
    "##;
    let config = config.replace("DRAWER_CONFIG", drawer_config);
    let config = Config::parse_mem(&config).unwrap();

    let mut f = Fixture::with_config(config);
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.add_output(1, (1280, 720));
    let id = f.add_client();

    let in_drawer = open_window(&mut f, id, "in-drawer", BLUE, (300, 600), None);
    do_action(&mut f, id, Action::MoveWindowToDrawer);
    do_action(&mut f, id, Action::OpenDrawer);
    let tiled = open_window(&mut f, id, "tiled", RED, (1200, 600), None);
    open_window(&mut f, id, "floating", GREEN, (100, 100), None);

    assert!(f.niri().layout.drawer().is_open());
    assert!(!f.niri().layout.drawer_has_focus());

    (f, id, Windows { tiled, in_drawer })
}

// Points of the output, by what is there in `set_up()`.
const TILED_BESIDE_DRAWER: (usize, usize) = (500, 300);
const DRAWER_WINDOW_OVER_TILED: (usize, usize) = (900, 500);
const DRAWER_PANEL_OVER_TILED: (usize, usize) = (1190, 500);
const DRAWER_PANEL: (usize, usize) = (1250, 700);
const FLOATING_OVER_DRAWER_WINDOW: (usize, usize) = (1150, 100);

#[track_caller]
fn assert_pixel(screen: &Screen, (x, y): (usize, usize), color: [u8; 4]) {
    assert_eq!(screen.at(x, y), color, "pixel at {x}, {y}");
}

#[test]
fn drawer_is_drawn_over_the_tiled_column_that_passes_under_it() {
    let (mut f, _id, _windows) = set_up();

    let screen = render(&mut f);
    assert_pixel(&screen, TILED_BESIDE_DRAWER, RED);
    assert_pixel(&screen, DRAWER_WINDOW_OVER_TILED, BLUE);
    assert_pixel(&screen, DRAWER_PANEL_OVER_TILED, MAGENTA);
    assert_pixel(&screen, DRAWER_PANEL, MAGENTA);
}

#[test]
fn closed_drawer_leaves_the_tiled_column_in_view() {
    let (mut f, id, _windows) = set_up();
    do_action(&mut f, id, Action::CloseDrawer);

    let screen = render(&mut f);
    assert_pixel(&screen, DRAWER_WINDOW_OVER_TILED, RED);
    assert_pixel(&screen, DRAWER_PANEL_OVER_TILED, RED);
}

#[test]
fn floating_workspace_window_is_drawn_over_the_drawer() {
    let (mut f, _id, _windows) = set_up();

    let screen = render(&mut f);
    assert_pixel(&screen, FLOATING_OVER_DRAWER_WINDOW, GREEN);
}

#[test]
fn dialog_of_a_drawer_window_is_drawn_over_the_drawer_columns_and_over_the_workspace() {
    let (mut f, id, windows) = set_up();
    // Wider than the Drawer. Centered on its parent it would pass the right edge of the output,
    // so it is 600 × 100 from (680, 266).
    let parent = Some(&windows.in_drawer);
    open_window(&mut f, id, "dialog", YELLOW, (600, 100), parent);

    let screen = render(&mut f);
    // Over the Drawer's column.
    assert_pixel(&screen, (900, 300), YELLOW);
    // Over the Drawer's panel.
    assert_pixel(&screen, (1250, 300), YELLOW);
    // Left of the Drawer, over the tiled column.
    assert_pixel(&screen, (700, 300), YELLOW);
    // And not beyond the dialog.
    assert_pixel(&screen, (670, 300), RED);
    assert_pixel(&screen, (900, 400), BLUE);
    // The floating workspace window stays above the Drawer.
    assert_pixel(&screen, FLOATING_OVER_DRAWER_WINDOW, GREEN);
}

#[test]
fn drawer_is_not_drawn_over_a_focused_fullscreen_window_unless_it_has_focus() {
    let (mut f, id, windows) = set_up();
    do_action(&mut f, id, Action::FocusTiling);
    do_action(&mut f, id, Action::FullscreenWindow);
    let window = f.client(id).window(&windows.tiled);
    window.set_size(1280, 720);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_complete_animations();

    let screen = render(&mut f);
    assert!(f.niri().layout.drawer().is_open());
    for point in [
        DRAWER_WINDOW_OVER_TILED,
        DRAWER_PANEL_OVER_TILED,
        DRAWER_PANEL,
        FLOATING_OVER_DRAWER_WINDOW,
    ] {
        assert_pixel(&screen, point, RED);
    }

    do_action(&mut f, id, Action::FocusDrawerToggle);
    assert!(f.niri().layout.drawer_has_focus());

    let screen = render(&mut f);
    assert_pixel(&screen, TILED_BESIDE_DRAWER, RED);
    assert_pixel(&screen, DRAWER_WINDOW_OVER_TILED, BLUE);
    assert_pixel(&screen, DRAWER_PANEL, MAGENTA);
}

#[test]
fn drawer_in_the_overview_is_drawn_over_a_miniature_floating_window() {
    let (mut f, id, _windows) = set_up();
    do_action(&mut f, id, Action::CloseDrawer);
    do_action(&mut f, id, Action::OpenOverview);

    // The overview draws the workspace at half size from (320, 180), so the miniature of the
    // floating window is 50 × 50 from (870, 205).
    let in_miniature = (895, 230);
    let screen = render(&mut f);
    assert_pixel(&screen, in_miniature, GREEN);

    // The Drawer is not zoomed: its window is where it is in the normal view, over the
    // miniature.
    do_action(&mut f, id, Action::OpenDrawer);
    let screen = render(&mut f);
    assert_pixel(&screen, in_miniature, BLUE);
    assert_pixel(&screen, DRAWER_PANEL, MAGENTA);
}

// A shadow that is green while the Drawer has focus and yellow while it has none. It is opaque from
// the Drawer's inner edge at x = 853 to x = 838, and gone by x = 808: the shadow's box reaches 30
// px past the edge, and its blur is 15 px to each side of the box's edge at x = 823.
const SHADOW: &str = r##"
    shadow {
        on
        color "#00ff00"
        inactive-color "#ffff00"
        softness 10
        spread 30
    }
"##;

// Points of the output below the tiled window, by what is there with `SHADOW`.
const SHADOW_BESIDE_DRAWER: (usize, usize) = (845, 680);
const WORKSPACE_PAST_SHADOW: (usize, usize) = (700, 680);

#[test]
fn drawer_shadow_is_drawn_on_the_workspace_beside_the_open_drawer() {
    let (mut f, _id, _windows) = set_up_with_drawer_config(SHADOW);

    let screen = render(&mut f);
    assert_pixel(&screen, SHADOW_BESIDE_DRAWER, YELLOW);
    assert_pixel(&screen, DRAWER_PANEL, MAGENTA);
    assert_pixel(&screen, DRAWER_WINDOW_OVER_TILED, BLUE);

    let (mut without, _id, _windows) = set_up();
    let without = render(&mut without);
    assert_eq!(
        screen.at(WORKSPACE_PAST_SHADOW.0, WORKSPACE_PAST_SHADOW.1),
        without.at(WORKSPACE_PAST_SHADOW.0, WORKSPACE_PAST_SHADOW.1),
        "the shadow must not reach this far"
    );
    assert_ne!(
        without.at(SHADOW_BESIDE_DRAWER.0, SHADOW_BESIDE_DRAWER.1),
        YELLOW,
        "the control has no shadow"
    );
}

#[test]
fn drawer_shadow_has_its_active_color_while_the_drawer_has_focus() {
    let (mut f, id, _windows) = set_up_with_drawer_config(SHADOW);
    do_action(&mut f, id, Action::FocusDrawerToggle);
    assert!(f.niri().layout.drawer_has_focus());

    let screen = render(&mut f);
    assert_pixel(&screen, SHADOW_BESIDE_DRAWER, GREEN);
}

#[test]
fn closed_drawer_draws_no_shadow() {
    let (mut f, id, _windows) = set_up_with_drawer_config(SHADOW);
    do_action(&mut f, id, Action::CloseDrawer);
    let screen = render(&mut f);

    let (mut without, id, _windows) = set_up();
    do_action(&mut without, id, Action::CloseDrawer);
    let without = render(&mut without);

    // The closed Drawer is just past the right edge of the output, where its shadow would
    // reach back in.
    for point in [SHADOW_BESIDE_DRAWER, DRAWER_PANEL, (1279, 680)] {
        assert_eq!(
            screen.at(point.0, point.1),
            without.at(point.0, point.1),
            "pixel at {point:?}"
        );
    }
}

// Adds a yellow bar of 32 px along the top edge of the output, with an exclusive zone. It is on
// the bottom layer, which is drawn below the Drawer, so that the test sees what the Drawer
// draws in the bar's strip.
fn add_top_bar(f: &mut Fixture, id: ClientId) {
    let layer = f.client(id).create_layer(None, Layer::Bottom, "bar");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 32)),
        exclusive_zone: Some(32),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer_of_color(rgb(YELLOW));
    layer.set_size(1280, 32);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_complete_animations();
}

#[test]
fn drawer_panel_runs_behind_a_bar_and_drawer_windows_stay_below_it() {
    let (mut f, id, _windows) = set_up();
    add_top_bar(&mut f, id);
    assert_eq!(f.niri().layout.drawer().area().loc.y, 32.);

    let screen = render(&mut f);
    // The bar's strip: the bar beside the Drawer, and the panel over the bar.
    assert_pixel(&screen, (500, 10), YELLOW);
    assert_pixel(&screen, (860, 10), MAGENTA);
    assert_pixel(&screen, (1270, 0), MAGENTA);
    // The Drawer's window is 16 px below the bar, with the panel in the gap.
    assert_pixel(&screen, (900, 40), MAGENTA);
    assert_pixel(&screen, (900, 60), BLUE);
    assert_pixel(&screen, DRAWER_PANEL, MAGENTA);
}

#[test]
fn drawer_shadow_does_not_show_before_the_drawer_starts_to_slide_in() {
    let (mut f, id, _windows) = set_up_with_drawer_config(SHADOW);
    do_action(&mut f, id, Action::CloseDrawer);
    let closed = render(&mut f);

    // The Drawer is still just past the right edge of the output at the start of the slide.
    helpers::do_action(&mut f, Action::OpenDrawer);
    assert!(f.niri().layout.drawer().is_visible());
    let screen = render(&mut f);

    let point = (1279, 680);
    assert_eq!(
        screen.at(point.0, point.1),
        closed.at(point.0, point.1),
        "pixel at {point:?}"
    );
}
