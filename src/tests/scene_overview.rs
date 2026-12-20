//! The Scene in the overview.

use std::time::Duration;

use niri_config::animations::{Curve, EasingParams, Kind};
use niri_config::{Color, Config, FloatOrInt, LayerRule};
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Anchor;

use super::client::LayerConfigureProps;
use super::scene::{
    act_and_wait, assert_color, at, config_with_viewpoints, draw_count, fog, render, set_time,
    set_up, set_up_showing, switch_workspace_and_wait, three_walls, BLUE, GRAY, GREEN, RED,
};
use super::scene_effects::{open_window, with_effect, xray};
use super::screen::TrackedOutput;
use super::*;

/// The gray workspace background color of these tests, at the opacity of the tint, over each wall
/// color.
const TINTED_RED: [u8; 4] = [194, 15, 15, 255];
const TINTED_BLUE: [u8; 4] = [15, 15, 194, 255];

/// A point on the miniature of the active workspace. On a 400 × 200 output the overview draws
/// that workspace at half size, from (100, 50) to (300, 150).
const ON_MINIATURE: (usize, usize) = (200, 100);
/// A point on the miniature of the workspace below the active one, which begins at y = 160.
const ON_NEXT_MINIATURE: (usize, usize) = (200, 180);
/// A point beside the miniatures, out of reach of their shadows.
const BESIDE: (usize, usize) = (20, 100);

/// A config with three workspace positions whose Viewpoints face the red, the blue, and the red
/// wall, a white backdrop, and an overview that opens in one second at a constant speed.
fn config() -> Config {
    let mut config = config_with_viewpoints(&["red", "blue"]);
    config.overview.backdrop_color = Color::from_rgba8_unpremul(255, 255, 255, 255);
    config.animations.overview_open_close.0.kind = Kind::Easing(EasingParams {
        duration_ms: 1000,
        curve: Curve::Linear,
    });
    config
}

/// Sets up a 400 × 200 output that shows the three walls.
fn set_up_walls(config: Config) -> Fixture {
    set_up_showing(config, three_walls())
}

/// Starts opening or closing the overview at time zero and advances to `msec` after it.
fn toggle_overview_and_wait(f: &mut Fixture, msec: u64) {
    act_and_wait(f, msec, |niri| niri.layout.toggle_overview());
}

#[test]
fn scene_fills_the_output_behind_tinted_miniatures() {
    let mut f = set_up_walls(config());

    // The normal view has no tint.
    let screen = render(&mut f);
    assert_color(at(&screen, ON_MINIATURE), RED);
    assert_color(at(&screen, BESIDE), RED);

    f.niri().layout.toggle_overview();
    f.niri_complete_animations();

    // The Scene shows in place of the backdrop, and each miniature tints it with the workspace
    // background color.
    let screen = render(&mut f);
    assert_color(at(&screen, BESIDE), RED);
    assert_color(at(&screen, ON_MINIATURE), TINTED_RED);
    assert_color(at(&screen, ON_NEXT_MINIATURE), TINTED_RED);
}

#[test]
fn tint_appears_with_the_progress_of_the_overview() {
    let mut f = set_up_walls(config());

    // Half-way open, the tint has half its opacity.
    toggle_overview_and_wait(&mut f, 500);
    let screen = render(&mut f);
    assert_color(at(&screen, (200, 100)), [224, 8, 8, 255]);
    assert_color(at(&screen, BESIDE), RED);

    f.niri_complete_animations();
    assert_color(at(&render(&mut f), ON_MINIATURE), TINTED_RED);

    toggle_overview_and_wait(&mut f, 500);
    assert_color(at(&render(&mut f), (200, 100)), [224, 8, 8, 255]);

    f.niri_complete_animations();
    assert_color(at(&render(&mut f), ON_MINIATURE), RED);
}

#[test]
fn opening_and_closing_the_overview_does_not_move_the_view() {
    // Without the shadows, which reach the point beside the miniatures while those are large.
    let mut config = config();
    config.overview.workspace_shadow.off = true;
    let mut f = set_up_walls(config);
    render(&mut f);
    let draws = draw_count(&mut f);

    // The view does not move, so the Scene is not drawn again.
    for msec in [250, 500, 1000] {
        toggle_overview_and_wait(&mut f, msec);
        assert_color(at(&render(&mut f), BESIDE), RED);
        f.niri_complete_animations();
        assert_color(at(&render(&mut f), BESIDE), RED);
    }
    assert_eq!(draw_count(&mut f), draws);
}

#[test]
fn changing_workspace_in_the_overview_moves_the_view() {
    let mut f = set_up_walls(config());
    f.niri().layout.toggle_overview();
    f.niri_complete_animations();
    assert_color(at(&render(&mut f), BESIDE), RED);

    // Half-way through the switch the view is half-way between the two Viewpoints, in front of
    // the green wall, as it is in the normal view.
    switch_workspace_and_wait(&mut f, 1, 500);
    assert_color(at(&render(&mut f), BESIDE), GREEN);

    f.niri_complete_animations();
    let screen = render(&mut f);
    assert_color(at(&screen, BESIDE), BLUE);
    assert_color(at(&screen, ON_MINIATURE), TINTED_BLUE);
}

#[test]
fn scene_is_drawn_once_for_a_frame_of_the_overview_whatever_the_number_of_miniatures() {
    let mut f = set_up_walls(config());
    f.niri().layout.switch_workspace(1, true);
    f.niri().layout.toggle_overview();
    f.niri_complete_animations();

    // Three miniatures are on screen: the active workspace and one on each side of it.
    let screen = render(&mut f);
    for point in [(200, 20), ON_MINIATURE, ON_NEXT_MINIATURE] {
        assert_color(at(&screen, point), TINTED_BLUE);
    }
    let draws = draw_count(&mut f);

    // A frame in which the view has moved draws the Scene once.
    switch_workspace_and_wait(&mut f, 2, 500);
    assert_color(at(&render(&mut f), BESIDE), GREEN);
    assert_eq!(draw_count(&mut f), draws + 1);

    // A frame in which it has not moved does not draw the Scene.
    render(&mut f);
    assert_eq!(draw_count(&mut f), draws + 1);
}

#[test]
fn dimming_does_not_change_the_tint() {
    let mut config = config();
    config.scene.dimming = FloatOrInt(0.5);
    let mut f = set_up_walls(config);
    f.niri().layout.toggle_overview();
    f.niri_complete_animations();

    // The red wall at half brightness, and the same gray tint over it as without dimming.
    let screen = render(&mut f);
    assert_color(at(&screen, BESIDE), [128, 0, 0, 255]);
    assert_color(at(&screen, ON_MINIATURE), [105, 15, 15, 255]);
}

#[test]
fn fog_does_not_change_the_tint() {
    let mut config = config();
    // The red wall is 2 away straight ahead, where this fog leaves half of its color: linear
    // 0.5 of red and of blue, which is 188 in sRGB.
    config.scene.fog = fog([0, 0, 255], 2.);
    let mut f = set_up_walls(config);
    let normal = render(&mut f);
    assert_color(at(&normal, ON_MINIATURE), [188, 0, 188, 255]);

    f.niri().layout.toggle_overview();
    f.niri_complete_animations();

    // The fogged Scene stays where it was, with the same gray tint over it as without fog.
    let screen = render(&mut f);
    assert_eq!(at(&screen, BESIDE), at(&normal, BESIDE));
    assert_color(at(&screen, ON_MINIATURE), [147, 15, 147, 255]);
}

#[test]
fn frames_of_the_opening_overview_leave_nothing_stale() {
    let mut f = set_up_walls(config());
    let mut tracked = TrackedOutput::new(&mut f, 1);
    tracked.render(&mut f);

    // The tint changes its opacity and its place from frame to frame.
    set_time(f.niri(), Duration::ZERO);
    f.niri().layout.toggle_overview();
    for msec in [0, 250, 500, 750, 1000] {
        set_time(f.niri(), Duration::from_millis(msec));
        f.niri().advance_animations();
        let screen = tracked.render(&mut f);
        let anew = render(&mut f);
        for point in [
            ON_MINIATURE,
            (60, 30),
            (200, 170),
            ON_NEXT_MINIATURE,
            BESIDE,
        ] {
            assert_eq!(
                at(&screen, point),
                at(&anew, point),
                "at {point:?}, {msec} ms"
            );
        }
    }
    assert_color(at(&tracked.render(&mut f), ON_MINIATURE), TINTED_RED);
}

#[test]
fn xray_in_the_overview_shows_the_workspace_background_color_and_not_the_tinted_scene() {
    let render = |effect| {
        let mut f = set_up_walls(with_effect(config(), effect));
        open_window(&mut f);
        f.niri().layout.toggle_overview();
        f.niri_complete_animations();
        render(&mut f)
    };
    // The window is drawn at half size, from (108, 58) to (208, 142).
    let window = (150, 100);
    let beside_window = (250, 100);

    // Without an effect the transparent window shows the miniature, which is the tinted Scene.
    let plain = render(None);
    assert_color(at(&plain, window), TINTED_RED);
    assert_color(at(&plain, beside_window), TINTED_RED);

    let with_xray = render(Some(xray()));
    assert_color(at(&with_xray, window), GRAY);
    assert_color(at(&with_xray, beside_window), TINTED_RED);
}

#[test]
fn surface_placed_within_the_backdrop_is_behind_the_scene() {
    let mut config = config();
    config.layer_rules.push(LayerRule {
        place_within_backdrop: Some(true),
        ..Default::default()
    });
    let mut f = set_up(config, (400, 200));
    let id = f.add_client();

    // A blue layer surface over the whole output, as a wallpaper tool makes it.
    let layer = f.client(id).create_layer(None, Layer::Background, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::all()),
        size: Some((0, 0)),
        exclusive_zone: Some(-1),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer_of_color([0, 0, 255]);
    layer.set_size(400, 200);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    // Without a Scene the surface is the backdrop of the overview, around the workspaces.
    f.niri().layout.toggle_overview();
    f.niri_complete_animations();
    let screen = render(&mut f);
    assert_color(at(&screen, BESIDE), BLUE);
    assert_color(at(&screen, ON_MINIATURE), GRAY);

    // The Scene stands in the place of the backdrop, in the overview and in the normal view.
    f.niri().show_scene(three_walls());
    let screen = render(&mut f);
    assert_color(at(&screen, BESIDE), RED);
    assert_color(at(&screen, ON_MINIATURE), TINTED_RED);

    f.niri().layout.toggle_overview();
    f.niri_complete_animations();
    assert_color(at(&render(&mut f), ON_MINIATURE), RED);
}
