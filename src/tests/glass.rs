//! Glass over the wallpaper, in xray mode.

use niri_config::{BackgroundEffectRule, Color, Config, FloatOrInt, Glass};
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Anchor;

use super::client::LayerConfigureProps;
use super::scene::{assert_color, at, base_config, set_up, BLUE, RED};
use super::scene_effects::{open_window, with_effect};
use super::screen::{render_output, Screen, TrackedOutput};
use super::*;

// The window that `open_window` opens spans x from 16 to 216 and y from 16 to 184. Behind it the
// wallpaper is red left of x = 116, blue from there to x = 230, and red from x = 230 on.

/// In the middle of the window, on the blue side of the split at x = 116.
const MIDDLE: (usize, usize) = (122, 100);
/// Two pixels inside the right edge of the window, 16 pixels left of the red beyond the edge.
const INSIDE_RIGHT_EDGE: (usize, usize) = (213, 100);

/// An xray effect with no noise and no saturation, so that colors stay exact. With `glass` it is
/// glass, which turns blur on; without, it is plain blur, the control.
fn effect(glass: bool) -> BackgroundEffectRule {
    BackgroundEffectRule {
        xray: Some(true),
        blur: (!glass).then_some(true),
        glass: glass.then_some(true),
        noise: Some(FloatOrInt(0.)),
        saturation: Some(FloatOrInt(1.)),
        ..Default::default()
    }
}

fn config(glass: Glass, effect: BackgroundEffectRule) -> Config {
    let mut config = with_effect(base_config(), Some(effect));
    config.layout.background_color = Color::from_rgba8_unpremul(0, 0, 255, 255);
    config.glass = glass;
    config
}

/// Opens a red background layer surface of the given width along the given edge.
fn red_stripe(f: &mut Fixture, edge: Anchor, width: u16) {
    let id = f.add_client();
    let layer = f.client(id).create_layer(None, Layer::Background, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(edge | Anchor::Top | Anchor::Bottom),
        size: Some((u32::from(width), 0)),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer_of_color([255, 0, 0]);
    layer.set_size(width, 200);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);
}

/// Sets up the wallpaper and the window on a 400 × 200 output.
fn set_up_window(config: Config) -> Fixture {
    let mut f = set_up(config, (400, 200));
    red_stripe(&mut f, Anchor::Left, 116);
    red_stripe(&mut f, Anchor::Right, 170);
    open_window(&mut f);
    f
}

fn render(glass: Glass, effect: BackgroundEffectRule) -> Screen {
    let mut f = set_up_window(config(glass, effect));
    render_output(&mut f, 1)
}

#[test]
fn clear_glass_bends_the_wallpaper_beyond_the_edge_in_and_leaves_the_middle_sharp() {
    let clear = Glass {
        frost: 0.,
        ..Default::default()
    };

    // Plain blur, the control, shows the blurred blue at both points.
    let blurred = render(clear, effect(false));
    let [r, _, b, _] = at(&blurred, INSIDE_RIGHT_EDGE);
    assert!(b > 150 && r < 100, "{:?}", at(&blurred, INSIDE_RIGHT_EDGE));
    let [r, _, _, _] = at(&blurred, MIDDLE);
    assert!(r > 40, "blur mixes in the red at x < 116");

    let glass = render(clear, effect(true));
    // Near the edge the window shows the red from beyond the edge.
    let [r, _, b, _] = at(&glass, INSIDE_RIGHT_EDGE);
    assert!(r > 200 && b < 100, "{:?}", at(&glass, INSIDE_RIGHT_EDGE));
    // The middle shows the sharp blue, tinted toward white by the default 0.08.
    assert_color(at(&glass, MIDDLE), [20, 20, 255, 255]);

    // Beside the window the wallpaper is as it is.
    assert_eq!(at(&glass, (300, 100)), RED);
    assert_eq!(at(&glass, (223, 190)), BLUE);
}

#[test]
fn glass_with_every_amount_at_zero_and_full_frost_draws_plain_blur() {
    let blurred = render(Glass::default(), effect(false));

    // With its defaults, glass differs from plain blur near the edge.
    let glass = render(Glass::default(), effect(true));
    assert_ne!(
        at(&glass, INSIDE_RIGHT_EDGE),
        at(&blurred, INSIDE_RIGHT_EDGE)
    );

    let flat = Glass {
        off: false,
        refraction: 0.,
        edge_width: 0.,
        chromatic_aberration: 0.,
        rim: 0.,
        frost: 1.,
        tint: 0.,
        light_angle: 0.,
    };
    let glass = render(flat, effect(true));
    let differ = (0..200)
        .flat_map(|y| (0..400).map(move |x| (x, y)))
        .find(|&point| at(&glass, point) != at(&blurred, point));
    assert_eq!(differ, None, "the first pixel that differs");
}

#[test]
fn rim_on_the_edge_that_faces_the_light_is_brighter_than_on_an_edge_at_right_angles() {
    // Lit from the top. With no frost and no tint, the rim alone makes the red wallpaper lighter
    // in green and blue.
    let glass = Glass {
        frost: 0.,
        tint: 0.,
        light_angle: 0.,
        ..Default::default()
    };
    let screen = render(glass, effect(true));

    // On the top edge and on the left edge, both over red.
    let [_, top, _, _] = at(&screen, (60, 16));
    let [_, left, _, _] = at(&screen, (16, 100));
    assert!(top > left + 40, "top {top}, left {left}");
    assert!(left > 0);
}

#[test]
fn turning_the_light_moves_the_brighter_rim_to_the_other_edges() {
    let rim = |light_angle| {
        let glass = Glass {
            frost: 0.,
            tint: 0.,
            light_angle,
            ..Default::default()
        };
        let screen = render(glass, effect(true));
        let [_, top, _, _] = at(&screen, (60, 16));
        let [_, left, _, _] = at(&screen, (16, 100));
        (top, left)
    };

    // Lit from the top, the top edge is the brighter one.
    let (top, left) = rim(0.);
    assert!(top > left + 40, "lit from the top: top {top}, left {left}");

    // Lit from the right, the left edge (opposite the light) is.
    let (top, left) = rim(90.);
    assert!(
        left > top + 40,
        "lit from the right: top {top}, left {left}"
    );
}

/// Asserts that two renders are the same, pixel for pixel.
#[track_caller]
fn assert_same_pixels(actual: &Screen, expected: &Screen) {
    let differ = (0..200)
        .flat_map(|y| (0..400).map(move |x| (x, y)))
        .find(|&point| at(actual, point) != at(expected, point));
    assert_eq!(
        differ.map(|point| (point, at(actual, point), at(expected, point))),
        None,
        "the first pixel that differs, and its colors"
    );
}

#[test]
fn glass_off_draws_plain_blur_on_a_surface_with_glass() {
    let off = Glass {
        off: true,
        ..Default::default()
    };
    let blurred = render(off, effect(false));
    let glass = render(off, effect(true));
    assert_same_pixels(&glass, &blurred);

    // The same holds when the rule leaves xray unset.
    let unset_xray = |effect: BackgroundEffectRule| BackgroundEffectRule {
        xray: None,
        ..effect
    };
    let blurred = render(off, unset_xray(effect(false)));
    let glass = render(off, unset_xray(effect(true)));
    assert_same_pixels(&glass, &blurred);
}

#[test]
fn changing_glass_on_a_config_reload_redraws_the_glass() {
    let clear = Glass {
        frost: 0.,
        ..Default::default()
    };
    let mut f = set_up_window(config(clear, effect(true)));
    let mut tracked = TrackedOutput::new(&mut f, 1);
    let before = tracked.render(&mut f);
    assert_color(at(&before, MIDDLE), [20, 20, 255, 255]);

    let tinted = Glass { tint: 0.5, ..clear };
    f.niri_state()
        .reload_config(Ok(config(tinted, effect(true))));
    let after = tracked.render(&mut f);
    assert_color(at(&after, MIDDLE), [128, 128, 255, 255]);
    assert_same_pixels(&after, &render_output(&mut f, 1));

    let off = Glass {
        off: true,
        ..tinted
    };
    f.niri_state().reload_config(Ok(config(off, effect(true))));
    let after = tracked.render(&mut f);
    assert_same_pixels(&after, &render(off, effect(false)));
}

#[test]
fn tint_moves_the_middle_toward_white_by_its_amount() {
    let glass = Glass {
        frost: 0.,
        tint: 0.5,
        ..Default::default()
    };
    let screen = render(glass, effect(true));

    // The sharp blue, half way to white.
    assert_color(at(&screen, MIDDLE), [128, 128, 255, 255]);
}

/// The widest run of pixels in a row that glass bends red into, where the same window without
/// refraction shows blue.
fn width_of_bend(glass: &Screen, unbent: &Screen) -> usize {
    let is_red = |[r, _, b, _]: [u8; 4]| r > b;
    (0..200)
        .map(|y| {
            (0..400)
                .filter(|&x| is_red(glass.at(x, y)) && !is_red(unbent.at(x, y)))
                .count()
        })
        .max()
        .unwrap()
}

#[test]
fn band_of_refraction_shrinks_with_the_window_in_the_overview() {
    let render = |refraction, overview| {
        let glass = Glass {
            refraction,
            chromatic_aberration: 0.,
            rim: 0.,
            frost: 0.,
            tint: 0.,
            ..Default::default()
        };
        let mut f = set_up(config(glass, effect(true)), (400, 200));
        // Red from 2 pixels beyond the right edge of the window.
        red_stripe(&mut f, Anchor::Right, 182);
        open_window(&mut f);
        if overview {
            f.niri().layout.toggle_overview();
            f.niri_complete_animations();
        }
        render_output(&mut f, 1)
    };

    let normal = width_of_bend(&render(28., false), &render(0., false));
    let zoomed_out = width_of_bend(&render(28., true), &render(0., true));
    assert!(normal >= 6, "{normal}");
    // The overview zooms out by half.
    assert!(
        (normal / 2 - 1..=normal / 2 + 1).contains(&zoomed_out),
        "{zoomed_out} in the overview, {normal} outside it"
    );
}

/// Opens a transparent 200 × 168 window with the given title.
fn open_titled_window(f: &mut Fixture, title: &str) {
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title(title);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(200, 168);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_complete_animations();
}

#[test]
fn a_rule_that_overrides_tint_changes_only_the_windows_it_matches() {
    let glass = Glass {
        frost: 0.,
        tint: 0.,
        ..Default::default()
    };
    let mut config = config(glass, effect(true));
    let rules = Config::parse_mem(
        r#"
        window-rule {
            match title="tinted"
            background-effect { tint 0.5; }
        }
        "#,
    )
    .unwrap()
    .window_rules;
    config.window_rules.extend(rules);

    // Two columns over the blue workspace background: x from 16 to 216 and from 232 to 432.
    let mut f = set_up(config, (480, 200));
    open_titled_window(&mut f, "plain");
    open_titled_window(&mut f, "tinted");
    let screen = render_output(&mut f, 1);

    assert_color(at(&screen, (116, 100)), [0, 0, 255, 255]);
    // The sharp blue, half way to white.
    assert_color(at(&screen, (332, 100)), [128, 128, 255, 255]);
}
