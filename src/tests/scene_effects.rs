//! Window background effects over the Scene.

use std::time::Duration;

use niri_config::{BackgroundEffectRule, Config, FloatOrInt, WindowRule};

use super::client::ClientId;
use super::scene::{
    advance_to, assert_color, at, base_config, config_with_fog, config_with_linear_fade,
    config_with_viewpoints, dispatch_until, half_way, rectangle, reload_without_waiting, scene,
    set_time, set_up, set_up_without_waiting, three_walls, Pipe, BLACK, BLUE, GRAY, GREEN, RED,
};
use super::screen::{render_output, Screen, TrackedOutput};
use super::*;
use crate::render_helpers::background_image::testing::TempDir;
use crate::scene::example;
use crate::scene::reader::{Mesh, Scene};

// The wall colors below, as they appear on screen. Linear 0.5 is 188 in sRGB.
const PURPLE: [u8; 4] = [188, 0, 255, 255];
const HALF_GREEN: [u8; 4] = [0, 188, 0, 255];

/// A point within the window that [`open_window`] opens, far from its edges.
const INSIDE: (usize, usize) = (116, 100);
/// A point beside that window.
const BESIDE: (usize, usize) = (320, 100);

/// The background effect of a rule that blurs what is behind the window, and changes it in no
/// other way.
fn blur_without_xray() -> BackgroundEffectRule {
    BackgroundEffectRule {
        xray: Some(false),
        blur: Some(true),
        noise: Some(FloatOrInt(0.)),
        saturation: Some(FloatOrInt(1.)),
        ..Default::default()
    }
}

pub(super) fn xray() -> BackgroundEffectRule {
    BackgroundEffectRule {
        xray: Some(true),
        ..Default::default()
    }
}

/// Gives every window the background effect, and turns off what else niri draws behind a window.
pub(super) fn with_effect(mut config: Config, effect: Option<BackgroundEffectRule>) -> Config {
    config.layout.focus_ring.off = true;
    config.layout.border.off = true;
    if let Some(background_effect) = effect {
        config.window_rules.push(WindowRule {
            background_effect,
            ..Default::default()
        });
    }
    config
}

/// Opens a window whose buffer is fully transparent, so that the screen shows its background
/// effect alone. On a 400 × 200 output the window is 200 × 168 from (16, 16).
pub(super) fn open_window(f: &mut Fixture) -> ClientId {
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(200, 168);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_complete_animations();
    id
}

/// A wall of one linear color that fills the view.
fn wall(color: [f32; 3]) -> Mesh {
    rectangle([-4., 4.], [-2., 2.], -1., color)
}

/// A Scene that is red on the left and blue on the right. On a 400 × 200 output the two meet at
/// x = 116, which is the middle of the window.
fn red_and_blue() -> Scene {
    scene(vec![
        rectangle([-4., -0.84], [-2., 2.], -1., [1., 0., 0.]),
        rectangle([-0.84, 4.], [-2., 2.], -1., [0., 0., 1.]),
    ])
}

#[test]
fn window_with_blur_and_no_xray_shows_the_blurred_scene() {
    let render = |effect| {
        let mut f = set_up(with_effect(base_config(), effect), (400, 200));
        f.niri().show_scene(red_and_blue());
        open_window(&mut f);
        render_output(&mut f, 1)
    };

    // Without an effect the transparent window shows the Scene as it is.
    let plain = render(None);
    assert_color(plain.at(106, 100), [255, 0, 0, 255]);
    assert_color(plain.at(126, 100), [0, 0, 255, 255]);

    // The blur mixes the red and the blue where they meet.
    let blurred = render(Some(blur_without_xray()));
    for x in [106, 126] {
        let [r, g, b, a] = blurred.at(x, 100);
        assert!(r > 40 && b > 40, "not a mix of red and blue: {r} {g} {b}");
        assert_eq!((g, a), (0, 255));
    }
    // It mixes them in the window alone.
    assert_color(at(&plain, BESIDE), [0, 0, 255, 255]);
    assert_color(at(&blurred, BESIDE), [0, 0, 255, 255]);
    assert_color(blurred.at(116, 190), plain.at(116, 190));
}

#[test]
fn xray_shows_the_workspace_background_color_and_not_the_scene() {
    let render = |effect| {
        let mut f = set_up(with_effect(base_config(), effect), (400, 200));
        f.niri().show_scene(scene(vec![wall([0.5, 0., 1.])]));
        open_window(&mut f);
        render_output(&mut f, 1)
    };

    let plain = render(None);
    assert_color(at(&plain, INSIDE), PURPLE);

    let xray_alone = render(Some(xray()));
    assert_color(at(&xray_alone, INSIDE), GRAY);
    assert_color(at(&xray_alone, BESIDE), PURPLE);

    // A rule that sets blur and leaves xray out gets xray.
    let blur = BackgroundEffectRule {
        blur: Some(true),
        noise: Some(FloatOrInt(0.)),
        saturation: Some(FloatOrInt(1.)),
        ..Default::default()
    };
    let xray_by_default = render(Some(blur));
    assert_color(at(&xray_by_default, INSIDE), GRAY);
    assert_color(at(&xray_by_default, BESIDE), PURPLE);
}

/// Asserts that the frame that `tracked` draws next is the frame that a draw of the whole output
/// gives, within the window and beside it.
#[track_caller]
fn assert_fresh(f: &mut Fixture, tracked: &mut TrackedOutput) -> Screen {
    let screen = tracked.render(f);
    let anew = render_output(f, 1);
    for point in [INSIDE, (30, 30), (200, 170), BESIDE] {
        assert_eq!(at(&screen, point), at(&anew, point), "at {point:?}");
    }
    screen
}

#[test]
fn blur_follows_the_scene_when_the_picture_of_the_scene_changes() {
    // Without saturation the window shows the Scene in gray, so its color tells the effect from
    // the Scene itself.
    let effect = BackgroundEffectRule {
        saturation: Some(FloatOrInt(0.)),
        ..blur_without_xray()
    };
    let mut f = set_up(with_effect(base_config(), Some(effect)), (400, 200));
    f.niri().show_scene(scene(vec![wall([0.5, 0., 1.])]));
    open_window(&mut f);
    let mut tracked = TrackedOutput::new(&mut f, 1);

    let is_gray = |[r, g, b, a]: [u8; 4]| r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2 && a == 255;

    let purple = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&purple, BESIDE), PURPLE);
    let behind_purple = at(&purple, INSIDE);
    assert!(is_gray(behind_purple), "{behind_purple:?}");
    assert_ne!(behind_purple, BLACK);

    // A frame with no change leaves the picture.
    let again = assert_fresh(&mut f, &mut tracked);
    assert_eq!(at(&again, INSIDE), behind_purple);

    // Another Scene takes the place of the first.
    f.niri().show_scene(scene(vec![wall([0., 0.5, 0.])]));
    let green = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&green, BESIDE), HALF_GREEN);
    let behind_green = at(&green, INSIDE);
    assert!(is_gray(behind_green), "{behind_green:?}");
    assert_ne!(behind_green, behind_purple);

    // A reload dims the Scene to half.
    let mut config = with_effect(base_config(), Some(effect));
    config.scene.dimming = FloatOrInt(0.5);
    reload_without_waiting(&mut f, config);
    let dimmed = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&dimmed, BESIDE), [0, 94, 0, 255]);
    let behind_dimmed = at(&dimmed, INSIDE);
    let [r, g, b, _] = behind_green.map(|c| c / 2);
    assert_color(behind_dimmed, [r, g, b, 255]);
}

#[test]
fn effects_treat_the_fogged_scene_as_they_treat_the_scene() {
    // The view meets no triangle behind the window or beside it, so both show the fog color
    // where they show the Scene.
    let out_of_view = rectangle([-1., 1.], [-1., 1.], 5., [1., 1., 1.]);
    const FOG: [u8; 4] = [0, 188, 0, 255];
    let fogged = |effect| with_effect(config_with_fog([0, 188, 0], 10.), effect);
    let render = |effect| {
        let mut f = set_up(fogged(effect), (400, 200));
        f.niri().show_scene(scene(vec![out_of_view.clone()]));
        open_window(&mut f);
        render_output(&mut f, 1)
    };

    let plain = render(None);
    assert_eq!(at(&plain, INSIDE), FOG);

    // Xray shows the workspace background color, as it does without fog.
    let xrayed = render(Some(xray()));
    assert_color(at(&xrayed, INSIDE), GRAY);
    assert_eq!(at(&xrayed, BESIDE), FOG);

    // Blur without xray blurs the fogged picture, which here is of one color.
    let blurred = render(Some(blur_without_xray()));
    assert_color(at(&blurred, INSIDE), FOG);
    assert_eq!(at(&blurred, BESIDE), FOG);

    // A reload that turns the fog on leaves nothing stale behind a blurring window.
    let effect = Some(blur_without_xray());
    let mut f = set_up(with_effect(base_config(), effect), (400, 200));
    f.niri().show_scene(scene(vec![out_of_view.clone()]));
    open_window(&mut f);
    let mut tracked = TrackedOutput::new(&mut f, 1);
    let clear = assert_fresh(&mut f, &mut tracked);
    assert_eq!(at(&clear, INSIDE), BLACK);

    reload_without_waiting(&mut f, fogged(effect));
    let in_fog = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&in_fog, INSIDE), FOG);
    assert_eq!(at(&in_fog, BESIDE), FOG);
}

/// Starts the fade-in of the hall over a red Positional background, behind a window with the
/// effect. The fade takes one second at a constant speed, and the clock is at its start.
fn set_up_fade(dir: &TempDir, effect: BackgroundEffectRule) -> Fixture {
    let pipe = Pipe::new(dir, "hall.glb");
    let config = with_effect(config_with_linear_fade(dir, Some(&pipe.path)), Some(effect));
    let mut f = set_up_without_waiting(config, (400, 200));
    open_window(&mut f);
    set_time(f.niri(), Duration::ZERO);

    pipe.write(&example::hall());
    dispatch_until(&mut f, "the Scene has loaded", |f| {
        !f.niri().is_scene_loading()
    });
    f
}

#[test]
fn blur_shows_the_scene_fading_in_over_the_positional_background() {
    let dir = TempDir::new("scene-effects-fade-blur");
    let mut f = set_up_fade(&dir, blur_without_xray());
    let mut tracked = TrackedOutput::new(&mut f, 1);

    let start = assert_fresh(&mut f, &mut tracked);
    assert_eq!(at(&start, INSIDE), RED);
    assert_eq!(at(&start, BESIDE), RED);

    advance_to(&mut f, 500);
    let middle = assert_fresh(&mut f, &mut tracked);

    advance_to(&mut f, 1000);
    let end = assert_fresh(&mut f, &mut tracked);
    assert_ne!(at(&end, INSIDE), RED);
    assert_eq!(at(&end, INSIDE)[3], 255);

    // The blur of a mix is the mix of the blurs, so half-way the window shows the red
    // half-way to the blurred Scene.
    assert_color(at(&middle, INSIDE), half_way(RED, at(&end, INSIDE)));
    assert_color(at(&middle, BESIDE), half_way(RED, at(&end, BESIDE)));
}

#[test]
fn xray_shows_the_workspace_background_color_while_the_scene_fades_in() {
    let dir = TempDir::new("scene-effects-fade-xray");
    let mut f = set_up_fade(&dir, xray());
    let mut tracked = TrackedOutput::new(&mut f, 1);

    for millis in [0, 500, 1000] {
        advance_to(&mut f, millis);
        let screen = assert_fresh(&mut f, &mut tracked);
        assert_color(at(&screen, INSIDE), GRAY);
    }
}

#[test]
fn blur_follows_the_scene_while_the_view_travels_after_a_workspace_moved() {
    // Without saturation the window shows the Scene in gray, so its color tells the effect from
    // the Scene itself.
    let effect = BackgroundEffectRule {
        saturation: Some(FloatOrInt(0.)),
        ..blur_without_xray()
    };
    let config = with_effect(config_with_viewpoints(&["red", "blue"]), Some(effect));
    let mut f = set_up(config, (400, 200));
    f.niri().show_scene(three_walls());
    open_window(&mut f);
    let mut tracked = TrackedOutput::new(&mut f, 1);

    let is_gray = |[r, g, b, a]: [u8; 4]| r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2 && a == 255;
    let camera_place = |f: &mut Fixture| {
        let output = f.niri_output(1);
        let mon = f.niri().layout.monitor_for_output(&output).unwrap();
        mon.camera_place()
    };

    assert_eq!(camera_place(&mut f), 0.);
    let red = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&red, BESIDE), RED);
    let behind_red = at(&red, INSIDE);
    assert!(is_gray(behind_red), "{behind_red:?}");

    // The active workspace moves to the second position. Its window stays on screen, and the
    // view starts where it was.
    set_time(f.niri(), Duration::ZERO);
    f.niri().layout.move_workspace_down();
    let active_idx = f
        .niri()
        .layout
        .active_monitor_ref()
        .unwrap()
        .active_workspace_idx();
    assert_eq!(active_idx, 1);
    assert_eq!(camera_place(&mut f), 0.);
    let start = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&start, BESIDE), RED);
    assert_color(at(&start, INSIDE), behind_red);

    // Halfway, the view is in front of the green wall.
    set_time(f.niri(), Duration::from_millis(500));
    f.niri().advance_animations();
    let green = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&green, BESIDE), GREEN);
    let behind_green = at(&green, INSIDE);
    assert!(is_gray(behind_green), "{behind_green:?}");
    assert_ne!(behind_green, behind_red);

    // Further on, the blue wall has come into the view from the right.
    set_time(f.niri(), Duration::from_millis(960));
    f.niri().advance_animations();
    assert_fresh(&mut f, &mut tracked);

    f.niri_complete_animations();
    let blue = assert_fresh(&mut f, &mut tracked);
    assert_color(at(&blue, BESIDE), BLUE);
    let behind_blue = at(&blue, INSIDE);
    assert!(is_gray(behind_blue), "{behind_blue:?}");
    assert_ne!(behind_blue, behind_green);
}

#[test]
fn blur_follows_the_scene_and_its_window_during_a_workspace_switch() {
    // Without saturation the window shows the Scene in gray, so its color tells the effect from
    // the Scene itself.
    let effect = BackgroundEffectRule {
        saturation: Some(FloatOrInt(0.)),
        ..blur_without_xray()
    };
    let config = with_effect(config_with_viewpoints(&["red", "blue"]), Some(effect));
    let mut f = set_up(config, (400, 200));
    f.niri().show_scene(three_walls());
    open_window(&mut f);
    let mut tracked = TrackedOutput::new(&mut f, 1);

    let is_gray = |[r, g, b, a]: [u8; 4]| r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2 && a == 255;
    // The frame that the tracker draws next must be the frame that a draw of the whole output
    // gives, in every pixel: the window and the Scene behind it both move.
    #[track_caller]
    fn assert_all_fresh(f: &mut Fixture, tracked: &mut TrackedOutput) -> Screen {
        let screen = tracked.render(f);
        let anew = render_output(f, 1);
        let stale = (0..200)
            .flat_map(|y| (0..400).map(move |x| (x, y)))
            .find(|&point| at(&screen, point) != at(&anew, point));
        assert_eq!(stale, None, "the first stale pixel");
        screen
    }

    let rest = assert_all_fresh(&mut f, &mut tracked);
    assert_color(at(&rest, BESIDE), RED);
    assert!(is_gray(at(&rest, INSIDE)));

    // A switch to the second workspace takes the window up and off the screen, while the view
    // travels from the red wall past the green one to the blue one.
    set_time(f.niri(), Duration::ZERO);
    f.niri().layout.switch_workspace(1, true);
    let mut behind = Vec::new();
    for millis in [0, 100, 250, 500] {
        advance_to(&mut f, millis);
        let screen = assert_all_fresh(&mut f, &mut tracked);
        // The top of the window is still on screen, with the blurred Scene behind it.
        let in_window = at(&screen, (116, 20));
        assert!(is_gray(in_window), "at {millis} ms: {in_window:?}");
        behind.push(in_window);
    }
    // The gray follows the color of the wall behind the window.
    assert_ne!(behind[0], behind[3]);
    let half = tracked.render(&mut f);
    assert_color(at(&half, BESIDE), GREEN);

    for millis in [750, 960] {
        advance_to(&mut f, millis);
        assert_all_fresh(&mut f, &mut tracked);
    }

    f.niri_complete_animations();
    let end = assert_all_fresh(&mut f, &mut tracked);
    assert_color(at(&end, BESIDE), BLUE);
    assert_color(at(&end, INSIDE), BLUE);
}
